SELECT o.region AS group_key, o.id AS row_id, o.amount AS value
FROM orders AS o
JOIN labels AS l ON l.order_id = o.id;
