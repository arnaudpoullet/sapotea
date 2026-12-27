-- Fixed roles, several per person. Code checks the permissions behind them.
DROP INDEX memberships_one_owner;
DROP INDEX invitations_one_owner;
ALTER TYPE organisation_role RENAME TO organisation_role_old;
CREATE TYPE organisation_role AS ENUM ('owner', 'operations', 'finance', 'support', 'pickup_point', 'courier');

-- A former member becomes support, which can look but not change anything.
ALTER TABLE memberships ADD COLUMN roles organisation_role[] CHECK (cardinality(roles) > 0);
UPDATE memberships SET roles = ARRAY[CASE WHEN role = 'owner' THEN 'owner' ELSE 'support' END]::organisation_role[];
ALTER TABLE memberships ALTER COLUMN roles SET NOT NULL, DROP COLUMN role;

ALTER TABLE invitations ADD COLUMN roles organisation_role[] CHECK (cardinality(roles) > 0);
UPDATE invitations SET roles = ARRAY[CASE WHEN role = 'owner' THEN 'owner' ELSE 'support' END]::organisation_role[];
ALTER TABLE invitations ALTER COLUMN roles SET NOT NULL, DROP COLUMN role;

DROP TYPE organisation_role_old;
CREATE UNIQUE INDEX memberships_one_owner ON memberships (organisation_id) WHERE 'owner' = ANY (roles);
CREATE UNIQUE INDEX invitations_one_owner ON invitations (organisation_id) WHERE 'owner' = ANY (roles);
