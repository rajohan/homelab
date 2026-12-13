-- Run with the transaction search path set to public, pg_catalog.
WITH objects(kind, name, definition) AS (
    SELECT 'relation', c.relname, concat_ws('|',c.relkind,c.relpersistence,c.relrowsecurity,c.relforcerowsecurity,c.reloptions)
      FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
     WHERE n.nspname='public' AND c.relkind IN ('r','p','v','m','S','f')
    UNION ALL
    SELECT 'column', c.relname||'.'||a.attname,
           concat_ws('|',format_type(a.atttypid,a.atttypmod),a.attnotnull,a.attidentity,a.attgenerated,
                         pg_get_expr(d.adbin,d.adrelid),col.collname)
      FROM pg_attribute a JOIN pg_class c ON c.oid=a.attrelid JOIN pg_namespace n ON n.oid=c.relnamespace
      LEFT JOIN pg_attrdef d ON d.adrelid=c.oid AND d.adnum=a.attnum
      LEFT JOIN pg_collation col ON col.oid=a.attcollation
     WHERE n.nspname='public' AND c.relkind IN ('r','p','v','m','f') AND a.attnum>0 AND NOT a.attisdropped
    UNION ALL
    -- PostgreSQL 19 dumps the depth BETWEEN as two comparisons. On restore
    -- it flattens their AND. Keep the revision 27 digest for those exact forms.
    SELECT 'constraint',c.relname||'.'||co.conname,
           CASE WHEN c.relname='mira_conversations' AND co.conname='mira_conversations_depth'
                  AND pg_get_constraintdef(co.oid,false)='CHECK (((depth >= 0) AND (depth <= 3) AND ((depth = 0) = (parent_run_id IS NULL))))'
                THEN 'CHECK ((((depth >= 0) AND (depth <= 3)) AND ((depth = 0) = (parent_run_id IS NULL))))'
                ELSE pg_get_constraintdef(co.oid,false) END
      FROM pg_constraint co JOIN pg_class c ON c.oid=co.conrelid JOIN pg_namespace n ON n.oid=c.relnamespace
     WHERE n.nspname='public'
    UNION ALL
    SELECT 'index',indexname,indexdef FROM pg_indexes WHERE schemaname='public'
    UNION ALL
    SELECT 'function',p.proname||'('||pg_get_function_identity_arguments(p.oid)||')',pg_get_functiondef(p.oid)
      FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname='public' AND p.prokind IN ('f','p')
    UNION ALL
    SELECT 'trigger',c.relname||'.'||t.tgname,concat_ws('|',t.tgenabled,pg_get_triggerdef(t.oid,false))
      FROM pg_trigger t JOIN pg_class c ON c.oid=t.tgrelid JOIN pg_namespace n ON n.oid=c.relnamespace
     WHERE n.nspname='public' AND NOT t.tgisinternal
    UNION ALL
    SELECT 'sequence',sequencename,concat_ws('|',data_type,start_value,min_value,max_value,increment_by,cycle,cache_size)
      FROM pg_sequences WHERE schemaname='public'
    UNION ALL
    SELECT 'sequence-owner',s.relname,c.relname||'.'||a.attname
      FROM pg_depend d JOIN pg_class s ON s.oid=d.objid AND s.relkind='S'
      JOIN pg_namespace n ON n.oid=s.relnamespace JOIN pg_class c ON c.oid=d.refobjid
      JOIN pg_attribute a ON a.attrelid=c.oid AND a.attnum=d.refobjsubid
     WHERE n.nspname='public' AND d.classid='pg_class'::regclass AND d.refclassid='pg_class'::regclass AND d.deptype IN ('a','i')
    UNION ALL
    SELECT 'enum',t.typname,e.enumsortorder::text||':'||e.enumlabel
      FROM pg_type t JOIN pg_enum e ON e.enumtypid=t.oid JOIN pg_namespace n ON n.oid=t.typnamespace WHERE n.nspname='public'
    UNION ALL
    SELECT 'view',viewname,definition FROM pg_views WHERE schemaname='public'
    UNION ALL
    SELECT 'policy',tablename||'.'||policyname,concat_ws('|',permissive,roles,cmd,qual,with_check)
      FROM pg_policies WHERE schemaname='public'
)
SELECT encode(sha256(convert_to(COALESCE(jsonb_agg(jsonb_build_array(kind,name,definition)
       ORDER BY kind COLLATE "C",name COLLATE "C",definition COLLATE "C")::text,'[]'),'UTF8')),'hex') AS digest FROM objects;
