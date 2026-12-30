WITH orders(id,region,amount) AS (
    VALUES (101,'TR',500),(102,'TR',500),(103,'TR',250)
)
SELECT region AS group_key, id AS row_id, amount AS value FROM orders;
