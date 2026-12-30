SELECT 1 AS id,
       CAST(COALESCE(SUM(amount), 0)
          - CASE WHEN SUM(amount) >= 80 THEN 30 ELSE 0 END AS BIGINT) AS total
FROM sales;
