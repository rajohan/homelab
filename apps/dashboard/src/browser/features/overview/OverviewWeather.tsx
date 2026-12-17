import {
    ActivityPanel,
    LoadingState,
    Notice,
    Popover,
    readFailed,
    RetryNotice,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import {
    ChevronDown,
    Cloud,
    CloudDrizzle,
    CloudFog,
    CloudLightning,
    CloudMoon,
    CloudOff,
    CloudRain,
    CloudSun,
    Moon,
    Snowflake,
    Sun,
} from "lucide-react";

import { api } from "../../api/client";
import { ForecastRow } from "./ForecastRow";

function condition(code: number, day = true) {
    if (code === 0) return { label: "Clear", Icon: day ? Sun : Moon };
    if (code === 1 || code === 2)
        return { label: "Partly cloudy", Icon: day ? CloudSun : CloudMoon };
    if (code === 3) return { label: "Overcast", Icon: Cloud };
    if (code === 45 || code === 48) return { label: "Fog", Icon: CloudFog };
    if ([51, 53, 55, 56, 57].includes(code))
        return { label: "Drizzle", Icon: CloudDrizzle };
    if ([61, 63, 65, 66, 67, 80, 81, 82].includes(code))
        return { label: "Rain", Icon: CloudRain };
    if ([71, 73, 75, 77, 85, 86].includes(code))
        return { label: "Snow", Icon: Snowflake };
    if ([95, 96, 99].includes(code))
        return { label: "Thunderstorms", Icon: CloudLightning };
    return { label: "Conditions unavailable", Icon: Cloud };
}
const weekday = new Intl.DateTimeFormat("en-GB", {
    timeZone: "Europe/Oslo",
    weekday: "long",
    day: "numeric",
    month: "short",
});
const temperature = (value: number) => `${Math.round(value)}°`;

/** Open today's conditions and the following three days without leaving Overview.
 * @returns A weather trigger and an anchored forecast panel.
 */
export function OverviewWeather() {
    const query = useQuery({
        queryKey: ["system", "weather"],
        queryFn: ({ signal }) => api.system.weather.query(undefined, { signal }),
        staleTime: 15 * 60_000,
        refetchInterval: 15 * 60_000,
        retry: false,
    });
    const weather = query.data;
    const failed = readFailed(query);
    const unavailable = !weather && failed;
    const current = weather
        ? condition(weather.code, weather.daylight)
        : { label: "Weather", Icon: Cloud };
    const forecast = "View Spydeberg weather forecast";
    const status = weather ? "Forecast may be out of date." : "Weather unavailable.";
    const WeatherIcon = failed ? CloudOff : current.Icon;
    return (
        <Popover
            label={failed ? `${status} ${forecast}` : forecast}
            layout="feed"
            triggerStyle="label"
            triggerClassName="@max-[30rem]/page-header:px-2"
            panelClassName="w-[min(24rem,calc(100vw-1rem))]"
            trigger={
                <>
                    <WeatherIcon
                        size={17}
                        className={
                            weather && failed ? "text-amber-300" : "text-accent-300"
                        }
                        aria-hidden="true"
                    />
                    {weather ? (
                        `${temperature(weather.temperature)}C`
                    ) : (
                        <span className="hidden @min-[22rem]/page-header:inline">
                            {unavailable ? "Weather unavailable" : "Weather…"}
                        </span>
                    )}
                    <ChevronDown size={13} aria-hidden="true" />
                </>
            }
        >
            {({ close }) => (
                <ActivityPanel
                    title="Spydeberg weather"
                    icon={WeatherIcon}
                    onClose={close}
                >
                    {weather && (
                        <ul className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card px-3">
                            <ForecastRow
                                title={failed ? "Last reading" : "Now"}
                                condition={current}
                            >
                                {temperature(weather.temperature)}C
                            </ForecastRow>
                            {weather.days.map((row) => (
                                <ForecastRow
                                    key={row.date}
                                    title={weekday.format(
                                        new Date(row.date + "T12:00:00Z")
                                    )}
                                    condition={condition(row.code)}
                                >
                                    <span className="sr-only">Low </span>
                                    {temperature(row.low)}
                                    <span className="text-primary-400"> / </span>
                                    <span className="sr-only">High </span>
                                    {temperature(row.high)}
                                </ForecastRow>
                            ))}
                        </ul>
                    )}
                    {query.isPending && !failed && (
                        <LoadingState size="sm" label="Loading forecast…" />
                    )}
                    {failed && (
                        <RetryNotice query={query}>
                            <Notice tone={weather ? "warning" : "danger"}>
                                {weather ? (
                                    <>
                                        Could not refresh. Last updated{" "}
                                        <Timestamp value={weather.fetchedAt} />
                                    </>
                                ) : (
                                    "Could not load the forecast."
                                )}
                            </Notice>
                        </RetryNotice>
                    )}
                    <a
                        className="mx-auto block w-fit text-center text-sm text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                        href="https://open-meteo.com/"
                        target="_blank"
                        rel="noreferrer"
                    >
                        Weather data by Open-Meteo
                    </a>
                </ActivityPanel>
            )}
        </Popover>
    );
}
