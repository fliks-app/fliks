-- Keyless image URLs are served until 8.0: drop the 30-day grace written by the image keys migration,
-- keeping an end an admin set earlier.
DELETE FROM "app_settings"
 WHERE "key" = 'images.keyless_until'
   AND CASE WHEN "key" = 'images.keyless_until'
            THEN "value"::timestamptz > (SELECT "installed_on" + interval '29 days' FROM "_sqlx_migrations" WHERE "version" = 1789000001300)
       END;
