-- PRO-340 (#597): the day a procedure's awaited amount was written off; NULL when it
-- was not. A date beside the status, never a status: the status keeps saying where the
-- payment stands.
ALTER TABLE procedure ADD COLUMN written_off_on TEXT NULL;
