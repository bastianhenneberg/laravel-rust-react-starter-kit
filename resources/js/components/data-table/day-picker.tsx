import { de } from 'react-day-picker/locale/de';
import { enUS } from 'react-day-picker/locale/en-US';

import { Calendar } from '../ui/calendar';

/** The month view of a date filter, loaded only when someone opens one... */
export default function DayPicker({
    day,
    language,
    onSelect,
}: {
    day: Date | undefined;
    language: string;
    onSelect: (day: Date | undefined) => void;
}) {
    return (
        <Calendar
            mode="single"
            selected={day}
            defaultMonth={day}
            captionLayout="dropdown"
            endMonth={lastMonth()}
            locale={language === 'de' ? de : enUS}
            onSelect={onSelect}
        />
    );
}

/** The last month its lists of months and years offer; without one, they end with this year. */
const lastMonth = () => new Date(new Date().getFullYear() + YEARS_AHEAD, 11);

/** How far ahead a day may be chosen: far enough for anything planned, not without end. */
const YEARS_AHEAD = 10;
