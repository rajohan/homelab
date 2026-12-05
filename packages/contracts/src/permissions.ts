import grantDetails from "./automationGrants.json";

export const capabilityDetails = grantDetails;
export type Capability = keyof typeof capabilityDetails;
