WITH windows AS (
  SELECT station, day, version, base_hour, old_window AS w
  FROM complete WHERE step_h = 1
)
SELECT station || '/' || day || '/' || version AS group_key,
       utc_hour AS row_id, temp_tenths_c AS value
FROM windows JOIN readings USING (station)
WHERE utc_hour >= base_hour + CAST(substr(w, 1, instr(w, ':') - 1) AS INTEGER) / 3600.0
  AND utc_hour < base_hour + CAST(substr(w, instr(w, ':') + 1) AS INTEGER) / 3600.0;
