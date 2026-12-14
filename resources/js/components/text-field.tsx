import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { type ComponentProps, type ReactNode } from 'react';

// A labeled input with its hint and the error the server names for it, as every form of the app lays them out.
export function TextField({
    id,
    label,
    hint,
    error,
    ...input
}: ComponentProps<typeof Input> & { id: string; label: ReactNode; hint?: ReactNode; error?: string }) {
    const hintId = hint ? `${id}_hint` : undefined;

    return (
        <Field data-invalid={error ? true : undefined}>
            <FieldLabel htmlFor={id}>{label}</FieldLabel>
            <Input id={id} aria-describedby={hintId} aria-invalid={error ? true : undefined} {...input} />
            {hint && <FieldDescription id={hintId}>{hint}</FieldDescription>}
            <FieldError>{error}</FieldError>
        </Field>
    );
}
