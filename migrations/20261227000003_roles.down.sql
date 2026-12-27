DROP INDEX memberships_one_owner;
DROP INDEX invitations_one_owner;
ALTER TYPE organisation_role RENAME TO organisation_role_new;
CREATE TYPE organisation_role AS ENUM ('owner', 'member');

ALTER TABLE memberships ADD COLUMN role organisation_role;
UPDATE memberships SET role = (CASE WHEN 'owner' = ANY (roles) THEN 'owner' ELSE 'member' END)::organisation_role;
ALTER TABLE memberships ALTER COLUMN role SET NOT NULL, DROP COLUMN roles;

ALTER TABLE invitations ADD COLUMN role organisation_role;
UPDATE invitations SET role = (CASE WHEN 'owner' = ANY (roles) THEN 'owner' ELSE 'member' END)::organisation_role;
ALTER TABLE invitations ALTER COLUMN role SET NOT NULL, DROP COLUMN roles;

DROP TYPE organisation_role_new;
CREATE UNIQUE INDEX memberships_one_owner ON memberships (organisation_id) WHERE role = 'owner';
CREATE UNIQUE INDEX invitations_one_owner ON invitations (organisation_id) WHERE role = 'owner';
