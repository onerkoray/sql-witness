CREATE TABLE entries(id INTEGER PRIMARY KEY, team TEXT NOT NULL, amount INTEGER NOT NULL);
CREATE INDEX entries_team_id ON entries(team,id);
INSERT INTO entries VALUES
 (1,'A',100),(2,'A',50),(3,'A',30),(4,'A',40),(5,'A',10),(6,'B',20);
CREATE TABLE holds(id INTEGER PRIMARY KEY, entry_id INTEGER NOT NULL, amount INTEGER);
INSERT INTO holds VALUES (81,2,50),(82,2,51),(83,3,30),(84,3,30),(85,6,NULL);
