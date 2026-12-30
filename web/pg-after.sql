WITH orders(id,region,amount) AS (
    VALUES (101,'TR',500),(102,'TR',500),(103,'TR',250)
), labels(order_id,label) AS (
    VALUES (101,'a'),(101,'b'),(103,'c')
)
SELECT o.region AS group_key, o.id AS row_id, o.amount AS value
FROM orders o JOIN labels l ON l.order_id = o.id;
