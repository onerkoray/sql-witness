CREATE TABLE units(id INTEGER PRIMARY KEY, parent_id INTEGER, amount INTEGER NOT NULL);
CREATE INDEX units_parent ON units(parent_id);
INSERT INTO units VALUES
    (10,NULL,100), (20,10,120), (30,10,80),
    (40,20,70), (50,30,30), (60,50,0),
    (70,NULL,900), (80,70,500);
