import { FieldError } from '@/components/ui/field';
import { ConfirmAccess } from '@/vendor/authentication/components/ConfirmAccess';
import { type AuthenticationConfirmation } from '@/wayfinder/pages';
import { usePage } from '@inertiajs/react';

// Giving or taking access needs the own password confirmed in the last 15 minutes, so a stranger at an open screen
// hands out none. Confirmed before the form is filled in, as confirming reloads the page and would lose what was typed.
export function AccessConfirmation({ confirmation }: { confirmation: AuthenticationConfirmation }) {
    const { errors } = usePage().props;

    return (
        <div className="grid gap-2">
            <ConfirmAccess confirmation={confirmation} />
            {errors.confirmation && <FieldError>{errors.confirmation}</FieldError>}
        </div>
    );
}
