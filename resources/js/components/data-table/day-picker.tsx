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
            locale={language === 'de' ? de : enUS}
            onSelect={onSelect}
        />
    );
}
