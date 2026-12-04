import * as v from "valibot";

import grantDetails from "./automationGrants.json";

export const capabilityDetails = grantDetails;
export type Capability = keyof typeof capabilityDetails;
export const capabilities = Object.keys(capabilityDetails) as Capability[];
export const capabilitySchema = v.picklist(capabilities);
