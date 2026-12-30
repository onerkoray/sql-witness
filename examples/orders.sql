CREATE TABLE orders(id INTEGER PRIMARY KEY, region TEXT NOT NULL, amount INTEGER NOT NULL);
CREATE TABLE labels(order_id INTEGER REFERENCES orders(id), label TEXT);
INSERT INTO orders VALUES (101, 'TR', 500), (102, 'TR', 500), (103, 'TR', 250);
INSERT INTO labels VALUES (101, 'a'), (101, 'b'), (103, 'c');
