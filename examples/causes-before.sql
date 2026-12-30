SELECT 1 AS id,
       CAST(COALESCE(SUM(amount), 0) AS BIGINT) AS total
FROM sales;
