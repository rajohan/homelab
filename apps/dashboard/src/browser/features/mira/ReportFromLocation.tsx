import { Modal, Notice } from "@homelab/ui";
import { useNavigate, useParams } from "@tanstack/react-router";
import * as v from "valibot";

import { ReportDetail } from "./ReportDetail";

/** Present the linked report over its mounted history.
 * @returns The detail dialog or a dismissible explanation for an invalid report link.
 */
export function ReportFromLocation() {
    const params = v.safeParse(
        v.object({ reportId: v.pipe(v.string(), v.uuid()) }),
        useParams({ from: "/reports/$reportId" })
    );
    const navigate = useNavigate();
    function close() {
        void navigate({ to: "/reports", resetScroll: false });
    }
    return params.success ? (
        <ReportDetail
            key={params.output.reportId}
            id={params.output.reportId}
            onClose={close}
        />
    ) : (
        <Modal title="Report" onClose={close}>
            <Notice tone="warning">
                Invalid report link. Close to browse report history.
            </Notice>
        </Modal>
    );
}
