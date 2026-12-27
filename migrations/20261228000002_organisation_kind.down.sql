DELETE FROM organisations WHERE kind = 'shopper';
ALTER TABLE organisations DROP COLUMN kind;
DROP TYPE organisation_kind;

DROP INDEX memberships_one_owner;
DROP INDEX invitations_one_owner;
ALTER TYPE organisation_role RENAME TO organisation_role_new;
CREATE TYPE organisation_role AS ENUM ('owner', 'operations', 'finance', 'support', 'pickup_point', 'courier');
ALTER TABLE memberships DROP CONSTRAINT memberships_roles_check, ALTER COLUMN roles TYPE organisation_role[] USING roles::text[]::organisation_role[], ADD CHECK (cardinality(roles) > 0);
ALTER TABLE invitations DROP CONSTRAINT invitations_roles_check, ALTER COLUMN roles TYPE organisation_role[] USING roles::text[]::organisation_role[], ADD CHECK (cardinality(roles) > 0);
DROP TYPE organisation_role_new;
CREATE UNIQUE INDEX memberships_one_owner ON memberships (organisation_id) WHERE 'owner' = ANY (roles);
CREATE UNIQUE INDEX invitations_one_owner ON invitations (organisation_id) WHERE 'owner' = ANY (roles);
