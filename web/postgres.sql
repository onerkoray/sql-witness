-- PostgreSQL 12+. Run as a single statement with psql -X -qAt -v ON_ERROR_STOP=1.
-- Synthetic demo. Replace orders, labels, old_rows, new_rows with your own sources.
WITH orders(id,region,amount) AS (
    VALUES (101,'TR',500),(102,'TR',500),(103,'TR',250)
), labels(order_id,label) AS (
    VALUES (101,'a'),(101,'b'),(103,'c')
), old_rows AS (
    SELECT region AS group_key, id AS row_id, amount AS value FROM orders
), new_rows AS (
    SELECT o.region AS group_key, o.id AS row_id, o.amount AS value
    FROM orders o JOIN labels l ON l.order_id=o.id
), entries AS MATERIALIZED (
    SELECT 0 AS side, json_build_array('before',group_key,row_id,value)::text AS line FROM old_rows
    UNION ALL
    SELECT 1, json_build_array('after',group_key,row_id,value)::text FROM new_rows
)
SELECT line FROM (
    SELECT side,line FROM entries
    UNION ALL
    SELECT 2,json_build_array('end',count(*) FILTER (WHERE side=0),count(*) FILTER (WHERE side=1))::text FROM entries
) export_rows ORDER BY side;
