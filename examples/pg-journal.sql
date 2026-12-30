-- Example installation for examples/orders.sql. Run once as a trusted schema
-- owner. Adapt the table names and reader role before installing elsewhere.
BEGIN;
CREATE SCHEMA sql_witness;
REVOKE ALL ON SCHEMA sql_witness FROM PUBLIC;
CREATE TABLE sql_witness.head (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    stream uuid NOT NULL DEFAULT pg_catalog.gen_random_uuid(),
    position bigint NOT NULL DEFAULT 0 CHECK (position >= 0)
);
INSERT INTO sql_witness.head DEFAULT VALUES;
CREATE TABLE sql_witness.events (
    seq bigint PRIMARY KEY,
    relation_id oid NOT NULL,
    operation text NOT NULL CHECK (operation IN ('INSERT','UPDATE','DELETE','TRUNCATE'))
);

-- A transactional counter prevents holes from rollback and out-of-order
-- commits. It serializes tracked writes until commit. No record values.
CREATE FUNCTION sql_witness.capture() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
DECLARE next_seq bigint;
BEGIN
    UPDATE sql_witness.head SET position = position + 1
    WHERE singleton RETURNING position INTO STRICT next_seq;
    INSERT INTO sql_witness.events VALUES (next_seq, TG_RELID, TG_OP);
    RETURN NULL;
END;
$$;
REVOKE ALL ON FUNCTION sql_witness.capture() FROM PUBLIC;
CREATE TRIGGER sw_changes AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON public.orders
FOR EACH STATEMENT EXECUTE FUNCTION sql_witness.capture();
CREATE TRIGGER sw_changes AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON public.labels
FOR EACH STATEMENT EXECUTE FUNCTION sql_witness.capture();
GRANT USAGE ON SCHEMA sql_witness TO witness_reader;
GRANT SELECT ON sql_witness.head, sql_witness.events TO witness_reader;
COMMIT;
