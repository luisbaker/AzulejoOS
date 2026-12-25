-- How tests/profile.db was made; every number in it is invented.
CREATE TABLE carrier_info (carrier_id INTEGER NOT NULL, mccmnc TEXT NOT NULL, imsi_prefix_xpattern TEXT DEFAULT "%", spn TEXT DEFAULT "%", plmn_name TEXT, gid1 TEXT DEFAULT "%", gid2 TEXT DEFAULT "%", preferred_apn TEXT, iccid_prefix TEXT, privilege_access_rule TEXT);
CREATE TABLE carrier_parent (carrier_id INTEGER NOT NULL UNIQUE, parent_id INTEGER NOT NULL);
CREATE TABLE confmap (carrier_id TEXT NOT NULL UNIQUE, parent_id TEXT, confman TEXT NOT NULL);
INSERT INTO carrier_info (carrier_id, mccmnc) VALUES (1, '00101'), (5, '00102');
INSERT INTO carrier_info (carrier_id, mccmnc, imsi_prefix_xpattern) VALUES (2, '00101', '00101_5%');
INSERT INTO carrier_info (carrier_id, mccmnc, spn) VALUES (3, '00103', 'Other');
INSERT INTO carrier_info (carrier_id, mccmnc, gid1) VALUES (3, '00103', '4E');
INSERT INTO carrier_info (carrier_id, mccmnc, iccid_prefix) VALUES (3, '00103', '8900');
WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 899) INSERT INTO carrier_info (carrier_id, mccmnc) SELECT 1000 + i, 310000 + i FROM n;
INSERT INTO carrier_parent VALUES (5, 3);
INSERT INTO confmap VALUES ('0', NULL, 'eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee'), ('1', NULL, '1111111111111111111111111111111111111111'), ('2', '1', '2222222222222222222222222222222222222222'), ('3', NULL, '3333333333333333333333333333333333333333');
