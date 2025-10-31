-- VEGA Demo SQL Script
-- Run this with: psql -h 127.0.0.1 -p 15432 -U vega -d vega -f demo.sql

\echo '🚀 VEGA Distributed SQL Database Demo'
\echo ''
\echo '1. Testing SELECT Query...'
SELECT * FROM test;

\echo ''
\echo '2. Testing INSERT...'
INSERT INTO users (id, name) VALUES (1, 'Alice');
INSERT INTO users (id, name) VALUES (2, 'Bob');
INSERT INTO users (id, name) VALUES (3, 'Charlie');

\echo ''
\echo '3. Testing UPDATE...'
UPDATE users SET name = 'Alice Smith' WHERE id = 1;

\echo ''
\echo '4. Testing DELETE...'
DELETE FROM users WHERE id = 3;

\echo ''
\echo '5. Testing Transaction Control...'
BEGIN;
INSERT INTO orders (id, user_id, amount) VALUES (1, 1, 100.50);
INSERT INTO orders (id, user_id, amount) VALUES (2, 2, 250.00);
COMMIT;

\echo ''
\echo '6. Testing Rollback...'
BEGIN;
UPDATE orders SET amount = 999.99 WHERE id = 1;
ROLLBACK;

\echo ''
\echo '✅ Demo Complete!'
\echo 'All SQL commands executed successfully!'
