WITH net AS (
    SELECT id, region, amount * 2 AS fee
    FROM orders
    WHERE amount > 0
)
SELECT region, SUM(fee) AS total
FROM net
GROUP BY region;
