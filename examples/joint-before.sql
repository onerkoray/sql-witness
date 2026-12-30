SELECT 1 AS id,
       CAST(COALESCE(SUM(amount), 0) AS BIGINT) AS total,
       COUNT(CASE WHEN id = 13 THEN 1 END) AS flagged
FROM sales;
