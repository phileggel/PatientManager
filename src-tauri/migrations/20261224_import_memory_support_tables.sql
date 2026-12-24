-- What the imports remember is held by support tables (#652, ADR-011): they name objects of
-- the contexts without a foreign key. excel_amount_type_mapping never had one; the bank
-- statement labels lost the one to the fund in 20261111 and lose here the one to the account.
-- The trigger goes with it: the account's deletion deletes its labels itself, in one
-- transaction (BAS-046).
-- SQLite cannot drop a constraint, so the table is rebuilt, every row kept. The account of a
-- label was guaranteed by the foreign key until now.

DROP TRIGGER trg_bank_account_delete_labels;

CREATE TABLE IF NOT EXISTS bank_fund_label_mapping_rebuilt (
    id               TEXT    PRIMARY KEY NOT NULL,
    bank_account_id  TEXT    NOT NULL,
    bank_label       TEXT    NOT NULL,
    fund_id          TEXT
);

INSERT INTO bank_fund_label_mapping_rebuilt (id, bank_account_id, bank_label, fund_id)
SELECT id, bank_account_id, bank_label, fund_id FROM bank_fund_label_mapping;

DROP TABLE bank_fund_label_mapping;

ALTER TABLE bank_fund_label_mapping_rebuilt RENAME TO bank_fund_label_mapping;

CREATE UNIQUE INDEX IF NOT EXISTS idx_bank_fund_label
    ON bank_fund_label_mapping(bank_account_id, bank_label);
