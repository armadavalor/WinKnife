import { setMonitorBrightness, setMonitorContrast } from "$lib/api";
import { createBrightnessQueue } from "$lib/brightnessQueue";

// A submitted gesture can finish even if the user leaves the page.
export const queueMonitorBrightness = createBrightnessQueue(setMonitorBrightness);

export const queueMonitorContrast = createBrightnessQueue(setMonitorContrast);
