SELECT p.region, p.account AS customer, SUM(p.amount) AS total
FROM payments AS p
WHERE p.channel <> 'old'
GROUP BY p.region, p.account;
