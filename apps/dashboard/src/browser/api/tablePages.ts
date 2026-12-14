import {
    incidentSortColumns,
    jobSortColumns,
    snapshotSortColumns,
    updateSortColumns,
} from "@homelab/contracts/generated/tools";
import { tablePage } from "@homelab/contracts/tableSort";

export const incidentPage = tablePage(incidentSortColumns);
export const snapshotPage = tablePage(snapshotSortColumns);
export const jobPage = tablePage(jobSortColumns);
export const softwarePage = tablePage(updateSortColumns);
