DROP TABLE invitation_sites;
DROP TABLE membership_sites;
ALTER TABLE invitations DROP COLUMN all_sites;
ALTER TABLE memberships DROP COLUMN all_sites;
DROP TABLE carrier_sites;
DROP TABLE sites;
DROP TYPE site_status;
DROP TYPE site_kind;
