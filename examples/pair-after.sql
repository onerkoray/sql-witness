SELECT 1 AS id, min(count(*), 1) AS n FROM orders WHERE amount = 507;
