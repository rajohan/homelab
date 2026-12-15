/** Shift a local date by calendar days, including short and long DST days.
 * @param day - Local date to copy.
 * @param amount - Signed number of calendar days.
 * @returns A new date preserving local time when possible.
 */
export function addDays(day: Date, amount: number) {
    const next = new Date(day);
    if (amount) next.setDate(next.getDate() + amount);
    return next;
}

/** Shift months, clipping the day to the last existing day of the target month.
 * @param day - Local date to copy.
 * @param amount - Signed number of months.
 * @returns The corresponding local date.
 */
export function addMonths(day: Date, amount: number) {
    const next = new Date(day);
    if (!amount) return next;
    const target = day.getMonth() + amount;
    const last = new Date(day);
    last.setMonth(target + 1, 0);
    next.setMonth(target, Math.min(day.getDate(), last.getDate()));
    return next;
}

/** Compare two local months.
 * @param a - First date.
 * @param b - Second date.
 * @returns Whether year and month agree.
 */
export function isSameMonth(a: Date, b: Date) {
    return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth();
}

/** Compare local dates independently of their times.
 * @param a - First date.
 * @param b - Second date.
 * @returns Whether the two dates refer to the same calendar day.
 */
export function isSameDay(a: Date, b: Date) {
    return isSameMonth(a, b) && a.getDate() === b.getDate();
}

/** Start the viewer's calendar month.
 * @param day - Any date in the month.
 * @returns The first day at local midnight.
 */
export function startOfMonth(day: Date) {
    const date = new Date(day);
    date.setDate(1);
    date.setHours(0, 0, 0, 0);
    return date;
}

/** Find the start of the row containing a calendar date.
 * @param date - The first day of the displayed month or a day in week view.
 * @returns Its Monday at the earliest valid local time.
 */
export function gridStart(date: Date) {
    const first = addDays(date, -((date.getDay() + 6) % 7));
    first.setHours(0, 0, 0, 0);
    return first;
}

/** Format a local day for navigation without applying a UTC offset.
 * @param day - Selected local calendar day.
 * @returns ISO date without a time component.
 */
export function dayKey(day: Date) {
    return [
        String(day.getFullYear()).padStart(4, "0"),
        String(day.getMonth() + 1).padStart(2, "0"),
        String(day.getDate()).padStart(2, "0"),
    ].join("-");
}
