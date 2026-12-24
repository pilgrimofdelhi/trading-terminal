-- What V66 could not say of a row's prices.
--
-- base:    the splits already in them when they were put down, [{day, factor, words}]: should the exchange take one
--          back, the prices are carried back over it as well.
-- doubt:   an alert's: where it was not clear which day's shares its price is of, and what was done, told to its owner
--          in the alert until its price is set again.
-- history: the prices of before each change by hand, with what they were scaled by: nothing put down is lost.
ALTER TABLE drawing ADD COLUMN base JSONB, ADD COLUMN history JSONB;
ALTER TABLE alert ADD COLUMN base JSONB, ADD COLUMN doubt JSONB, ADD COLUMN history JSONB;
