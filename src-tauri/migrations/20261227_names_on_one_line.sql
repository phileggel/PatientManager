-- EXI-086 (#1172): the names of patients and funds that an earlier version of the Excel import
-- recorded with a control character, a line break most of all, are put on one line, as the
-- import now does (EXI-085). `flat` turns each control character into a line break, `tidied`
-- removes the spaces, non-breaking ones included, and the line breaks next to one, and the
-- one left becomes a space. Any other name is left as it is; run again, it changes nothing.
-- IRREVERSIBLE: the control characters of the names are not kept.

WITH RECURSIVE flat (id, name, code) AS (
    SELECT id, name, 1 FROM patient
    WHERE name GLOB '*[' || char(1) || '-' || char(31) || char(127) || '-' || char(159) || ']*'
    UNION ALL
    SELECT id, replace(name, char(code), char(10)), iif(code = 31, 127, code + 1)
    FROM flat WHERE code <= 159
),
tidied (id, name) AS (
    SELECT id, name FROM flat WHERE code = 160
    UNION ALL
    SELECT id, replace(replace(replace(replace(replace(replace(replace(name,
        ' ' || char(10), char(10)), char(10) || ' ', char(10)),
        char(160) || char(10), char(10)), char(10) || char(160), char(10)),
        char(8239) || char(10), char(10)), char(10) || char(8239), char(10)),
        char(10) || char(10), char(10))
    FROM tidied
    WHERE name GLOB '*[ ' || char(160) || char(8239) || char(10) || ']' || char(10) || '*'
       OR name GLOB '*' || char(10) || '[ ' || char(160) || char(8239) || ']*'
)
UPDATE patient
SET name = (
    SELECT trim(replace(tidied.name, char(10), ' '), ' ' || char(160) || char(8239))
    FROM tidied
    WHERE tidied.id = patient.id
    ORDER BY length(tidied.name)
    LIMIT 1
)
WHERE id IN (SELECT id FROM tidied);

WITH RECURSIVE flat (id, name, code) AS (
    SELECT id, name, 1 FROM fund
    WHERE name GLOB '*[' || char(1) || '-' || char(31) || char(127) || '-' || char(159) || ']*'
    UNION ALL
    SELECT id, replace(name, char(code), char(10)), iif(code = 31, 127, code + 1)
    FROM flat WHERE code <= 159
),
tidied (id, name) AS (
    SELECT id, name FROM flat WHERE code = 160
    UNION ALL
    SELECT id, replace(replace(replace(replace(replace(replace(replace(name,
        ' ' || char(10), char(10)), char(10) || ' ', char(10)),
        char(160) || char(10), char(10)), char(10) || char(160), char(10)),
        char(8239) || char(10), char(10)), char(10) || char(8239), char(10)),
        char(10) || char(10), char(10))
    FROM tidied
    WHERE name GLOB '*[ ' || char(160) || char(8239) || char(10) || ']' || char(10) || '*'
       OR name GLOB '*' || char(10) || '[ ' || char(160) || char(8239) || ']*'
)
UPDATE fund
SET name = (
    SELECT trim(replace(tidied.name, char(10), ' '), ' ' || char(160) || char(8239))
    FROM tidied
    WHERE tidied.id = fund.id
    ORDER BY length(tidied.name)
    LIMIT 1
)
WHERE id IN (SELECT id FROM tidied);
