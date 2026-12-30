SELECT region, count(*) AS orders, sum(amount) AS total
FROM orders GROUP BY region;
