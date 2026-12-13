-- REF-250 (#600): a linked refund — the fund took the money back itself, through a
-- negative line of its statement — has no bank entry, so `refund_bank_transfer_id`
-- becomes optional. SQLite cannot drop a NOT NULL, so the table is rebuilt; no other
-- table refers to it. Every row is kept as it is; the two foreign keys that had no
-- index get one.
-- IRREVERSIBLE: once a linked refund is recorded, NOT NULL cannot come back.

CREATE TABLE IF NOT EXISTS procedure_refund_rebuilt (
    id                              TEXT PRIMARY KEY NOT NULL,
    source_procedure_id             TEXT NOT NULL REFERENCES procedure(id),
    refund_procedure_id             TEXT NOT NULL REFERENCES procedure(id),
    refund_fund_payment_group_id    TEXT NOT NULL REFERENCES fund_payment_group(id),
    refund_bank_transfer_id         TEXT REFERENCES bank_transfer(id),
    refund_date                     TEXT NOT NULL,
    reason                          TEXT,
    previous_payment_status         TEXT NOT NULL
);

INSERT INTO procedure_refund_rebuilt (
    id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id,
    refund_bank_transfer_id, refund_date, reason, previous_payment_status
)
SELECT
    id, source_procedure_id, refund_procedure_id, refund_fund_payment_group_id,
    refund_bank_transfer_id, refund_date, reason, previous_payment_status
FROM procedure_refund;

DROP TABLE procedure_refund;

ALTER TABLE procedure_refund_rebuilt RENAME TO procedure_refund;

CREATE INDEX IF NOT EXISTS idx_procedure_refund_source
    ON procedure_refund(source_procedure_id);

CREATE INDEX IF NOT EXISTS idx_procedure_refund_group
    ON procedure_refund(refund_fund_payment_group_id);

CREATE INDEX IF NOT EXISTS idx_procedure_refund_refund_procedure
    ON procedure_refund(refund_procedure_id);

CREATE INDEX IF NOT EXISTS idx_procedure_refund_bank_transfer
    ON procedure_refund(refund_bank_transfer_id);
