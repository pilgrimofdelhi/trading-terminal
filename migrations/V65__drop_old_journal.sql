-- The retired chart-drawn crypto journal (V29, V31, V36, V43): its rows were
-- mock data, and nothing reads or writes them any more. Its indexes go with
-- the tables; nothing references them (journal_trade's own drawing_id key to
-- `drawing` goes too).
DROP TABLE IF EXISTS journal_review;
DROP TABLE IF EXISTS journal_trade;
