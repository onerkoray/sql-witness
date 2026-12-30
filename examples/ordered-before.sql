SELECT region AS group_key, id AS row_id, amount AS value
FROM orders
ORDER BY group_key COLLATE BINARY, row_id COLLATE BINARY, value;
