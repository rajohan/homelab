import type { HttpContracts } from "@homelab/contracts/generated/http";
import {
    checkAuthAccountOutput,
    checkAuthSessionOutput,
} from "@homelab/contracts/generated/httpValidators";
import * as v from "valibot";

export type AccountSnapshot = HttpContracts["authAccount"]["output"];
export type ActivityPage = HttpContracts["authActivity"]["output"];
export type ActivityCategory = NonNullable<
    HttpContracts["authActivity"]["query"]["category"]
>;
export const accountSchema = v.custom<AccountSnapshot>(checkAuthAccountOutput);
export const sessionSchema =
    v.custom<HttpContracts["authSession"]["output"]>(checkAuthSessionOutput);
