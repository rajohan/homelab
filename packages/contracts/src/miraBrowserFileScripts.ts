import checkBrowserFileInputSource from "./browser/checkBrowserFileInput.js.txt" with { type: "text" };
import fetchBrowserFileLinkSource from "./browser/fetchBrowserFileLink.js.txt" with { type: "text" };
// Fixed isolated-world functions used by both browser hosts.
import sampleBrowserFileGestureSource from "./browser/sampleBrowserFileGesture.js.txt" with { type: "text" };

export const sampleBrowserFileGesture = sampleBrowserFileGestureSource.trimEnd();
export const checkBrowserFileInput = checkBrowserFileInputSource.trimEnd();
export const fetchBrowserFileLink = fetchBrowserFileLinkSource.trimEnd();
