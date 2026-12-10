ALTER TABLE building DROP CONSTRAINT IF EXISTS building_level_check;
ALTER TABLE building ADD CONSTRAINT building_level_check
    CHECK (level >= 0 AND level <= CASE WHEN building_type = 8 THEN 11 ELSE 10 END);
