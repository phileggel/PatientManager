-- PRO-221, PRO-222 (#1282): how a procedure is to be paid, beside how it was. One recorded
-- before is to be paid by its fund, except one a direct payment settled, which keeps that
-- payment's method.
ALTER TABLE procedure ADD COLUMN expected_payment_method TEXT NOT NULL DEFAULT 'FUND'
    CHECK (expected_payment_method IN ('FUND', 'CHECK', 'BANK_CARD', 'CASH'));

UPDATE procedure
SET expected_payment_method = payment_method
WHERE payment_status = 'DIRECTLY_PAYED'
  AND payment_method IN ('CHECK', 'BANK_CARD', 'CASH');
