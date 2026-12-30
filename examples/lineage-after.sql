WITH net AS (
    SELECT id, region, amount * 2 AS fee
    FROM orders
    WHERE amount > 0
)
SELECT n.region, SUM(n.fee) AS total
FROM net AS n JOIN labels AS l ON l.order_id = n.id
GROUP BY n.region;
