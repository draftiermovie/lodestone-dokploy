-- Databases are now their own kind of server (`kind = 'database'`, engine in
-- `software`) instead of service templates. Remove the "Databases" collection
-- that was created automatically for the old templates, unless an admin has
-- added other services to it. Servers created from those templates keep
-- working as they are.
DELETE FROM collection_members
 WHERE service_id IN ('postgres', 'mysql', 'mariadb', 'mongodb', 'redis', 'valkey')
   AND CAST(collection_id AS TEXT) IN (
       SELECT value FROM panel_settings WHERE key = 'setup.databases_collection'
   );

DELETE FROM collections
 WHERE CAST(id AS TEXT) IN (
       SELECT value FROM panel_settings WHERE key = 'setup.databases_collection'
   )
   AND NOT EXISTS (
       SELECT 1 FROM collection_members m WHERE m.collection_id = collections.id
   );
