SELECT o.region, count(*) AS orders, sum(o.amount) AS total
FROM orders o JOIN labels l ON l.order_id = o.id
GROUP BY o.region;
