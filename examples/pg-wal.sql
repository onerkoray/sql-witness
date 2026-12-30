-- Disposable database only, wal_level=logical. Create witness_reader and
-- a separate LOGIN REPLICATION role first. Use a dedicated slot per state.
CREATE TABLE public.wal_sales(id integer PRIMARY KEY, team integer NOT NULL, amount bigint NOT NULL);
CREATE TABLE public.wal_tags(id integer PRIMARY KEY, label text NOT NULL);
INSERT INTO public.wal_sales SELECT n, n%16, 100 FROM generate_series(1,128) AS n;
INSERT INTO public.wal_tags VALUES (1,'alpha');
GRANT SELECT ON public.wal_sales, public.wal_tags TO witness_reader;
CREATE PUBLICATION sw_test_pub FOR TABLE public.wal_sales, public.wal_tags;
-- Run separately in autocommit. Drop the slot when finished to stop retaining WAL.
SELECT * FROM pg_create_logical_replication_slot('sw_test','pgoutput');
