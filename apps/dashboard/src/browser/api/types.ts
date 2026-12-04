export interface CursorPage<Row> {
    rows: Row[];
    nextCursor: string | null;
}
export interface RecordId {
    id: string;
}
