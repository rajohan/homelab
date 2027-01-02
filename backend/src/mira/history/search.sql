-- Use the original expression for matching and ranking. For snippets, quote
-- each distinct lexeme as one operand, even for hyphenated words or operators.
, hits AS MATERIALIZED (
    SELECT chat, title, id, role, author, created_at, body,
           ts_rank_cd(to_tsvector('simple', body), q) AS score
    FROM reply CROSS JOIN websearch_to_tsquery('simple', $3) q
    WHERE NOT current_chat AND source_state = 'completed'
      AND to_tsvector('simple', source_body) @@ q AND to_tsvector('simple', body) @@ q
    ORDER BY score DESC, id DESC LIMIT 9
)
SELECT jsonb_build_object(
    'conversationId',chat, 'title',title, 'messageId',id, 'role',role,
    'author',author, 'createdAt',created_at, 'source','/mira/'||chat::text,
    'excerpt',left(ts_headline('simple', body,
        (SELECT string_agg(array_to_tsvector(ARRAY[lexeme])::text, ' | ')::tsquery
         FROM unnest(to_tsvector('simple', $3))),
        'StartSel="",StopSel="",MaxWords=90,MinWords=30,MaxFragments=2'),2400))
FROM hits ORDER BY score DESC, id DESC
