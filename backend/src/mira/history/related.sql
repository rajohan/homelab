-- Use only words from the request, without interpreting search operators.
-- A single shared word is too weak to bring another chat into this one.
, terms AS (
    SELECT lexeme FROM unnest(to_tsvector('simple', left($3, 1200)))
    WHERE length(lexeme) BETWEEN 3 AND 48
      AND length(to_tsvector('norwegian', lexeme)) > 0
      AND length(to_tsvector('english', lexeme)) > 0
    ORDER BY length(lexeme) DESC, lexeme LIMIT 12
), search AS (
    -- Match any pair before taking recent candidates. Otherwise one common
    -- word can push every relevant reply out of the window.
    SELECT string_agg((plainto_tsquery('simple', a.lexeme) &&
                       plainto_tsquery('simple', b.lexeme))::text, ' | ')::tsquery AS q
    FROM terms a JOIN terms b ON a.lexeme < b.lexeme HAVING count(*) > 0
), candidates AS MATERIALIZED (
    SELECT chat, title, id, role, author, created_at, body
    FROM reply
    -- Keep the partial GIN predicate and a single index search key visible to PostgreSQL.
    WHERE NOT current_chat AND source_state = 'completed'
      AND to_tsvector('simple', source_body) @@ (SELECT q FROM search)
    ORDER BY id DESC LIMIT 48
), ranked AS MATERIALIZED (
    SELECT candidates.*, cardinality(ARRAY(
        SELECT lexeme FROM terms INTERSECT SELECT unnest(tsvector_to_array(to_tsvector('simple', body)))
    )) AS score FROM candidates
), best AS (
    SELECT DISTINCT ON (chat) * FROM ranked WHERE score >= 2
    ORDER BY chat, score DESC, id DESC
)
SELECT jsonb_build_object(
    'source','/mira/'||chat::text, 'title', left(title,120), 'messageId',id,
    'role',role, 'author',author, 'createdAt',created_at,
    -- Locating fragments for an OR of pairs can expand every combination
    -- of matches. The reply already qualified. Locate each word just once.
    'excerpt',left(ts_headline('simple', body,
        (SELECT string_agg(array_to_tsvector(ARRAY[lexeme])::text, ' | ')::tsquery FROM terms),
        'StartSel="",StopSel="",MaxWords=56,MinWords=16,MaxFragments=2'),480))
FROM best ORDER BY score DESC, id DESC LIMIT 2
