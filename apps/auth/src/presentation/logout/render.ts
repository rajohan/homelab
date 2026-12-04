import { readFileSync } from "node:fs";

import { buildLogoutDocuments } from "./logoutDocument";

process.stdout.write(JSON.stringify(buildLogoutDocuments(readFileSync(0, "utf8"))));
