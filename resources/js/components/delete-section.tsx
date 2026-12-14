import { ConfirmDialog } from '@/components/confirm-dialog';
import { FormSection } from '@/components/form-section';
import { Button } from '@/components/ui/button';
import { Field, FieldError } from '@/components/ui/field';
import { useConfirmedChange } from '@/hooks/use-confirmed-change';

// The section at the end of a form that deletes what the form edits, after a dialog asked: its button bears the
// section's title, and a refusal shows beneath it.
export function DeleteSection({
    title,
    description,
    question,
    cancel,
    confirm,
    destroy,
    error,
}: {
    title: string;
    description: string;
    question: string;
    cancel: string;
    confirm: string;
    destroy: string;
    error?: string;
}) {
    const change = useConfirmedChange();

    return (
        <FormSection title={title} description={description}>
            <Field data-invalid={error ? true : undefined}>
                <div>
                    <Button type="button" variant="destructive" onClick={() => change.ask(true)}>
                        {title}
                    </Button>
                </div>
                <FieldError>{error}</FieldError>
            </Field>

            <ConfirmDialog
                open={change.asking}
                title={question}
                description={description}
                cancel={cancel}
                confirm={confirm}
                destructive
                processing={change.processing}
                onCancel={change.cancel}
                onConfirm={() => change.send('delete', destroy)}
            />
        </FormSection>
    );
}
