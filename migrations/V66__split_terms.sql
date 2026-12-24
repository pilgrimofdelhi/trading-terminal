-- A stock's bars are scaled back at every split, bonus and consolidation, so a
-- price kept beside them has to be told of which day's shares it is.
--
-- basis_day: the day (days since the epoch, Mumbai's) whose terms the prices
--            were put down in. NULL for a row of before this: its created_at.
-- splits:    the actions its prices are scaled by since, [{day, factor, words}]:
--            what the prices are, always, is `original` times their product.
-- original:  the prices as they were put down, kept from the first scaling on.
--
-- Nothing is rewritten here: a row is looked at when it is next read.
ALTER TABLE drawing ADD COLUMN basis_day BIGINT, ADD COLUMN splits JSONB, ADD COLUMN original JSONB;
ALTER TABLE alert ADD COLUMN basis_day BIGINT, ADD COLUMN splits JSONB, ADD COLUMN original JSONB;
