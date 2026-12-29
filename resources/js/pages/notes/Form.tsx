import { ChangedMeanwhileNotice } from '@/components/changed-meanwhile-notice';
import { DeleteSection } from '@/components/delete-section';
import { FormFooter, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { TextField } from '@/components/text-field';
import { Button } from '@/components/ui/button';
import { Field, FieldError, FieldLabel } from '@/components/ui/field';
import { Textarea } from '@/components/ui/textarea';
import { useShownValues } from '@/hooks/use-shown-values';
import { lines, oneLine } from '@/lib/field-value';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { Form as InertiaForm, Link } from '@inertiajs/react';
import { type PageProps } from '@/wayfinder/pages';
import { type ComponentRef, useRef } from 'react';

type Written = { title: string; body: string };

export default function Form(props: PageProps<'notes/Form'>) {
    return <NoteForm key={props.action} {...props} />;
}

function NoteForm({ note, action, back }: PageProps<'notes/Form'>) {
    const { t } = useTranslation();
    const form = useRef<ComponentRef<typeof InertiaForm<Record<string, unknown>>>>(null);
    const { shown, values, changedMeanwhile, key } = useShownValues(shownAs(note), form, entered);

    return (
        <>
            <PageHeader title={note ? note.title : t('New note')} />

            {changedMeanwhile && <ChangedMeanwhileNotice />}

            <InertiaForm
                ref={form}
                action={action}
                method={note ? 'put' : 'post'}
                transform={(data) => (note ? changes(entered(data), shown) : entered(data))}
                className="flex flex-col gap-6"
            >
                {({ errors, processing }) => (
                    <>
                        <FormSection
                            title={t('Note')}
                            description={t(
                                'A note the whole team reads. Whoever may keep notes changes and deletes every note.',
                            )}
                        >
                            <TextField
                                key={key('title')}
                                id="title"
                                name="title"
                                label={t('Title')}
                                error={errors.title}
                                required
                                maxLength={200}
                                autoFocus={!note}
                                defaultValue={values.title}
                            />
                            <Field data-invalid={errors.body ? true : undefined}>
                                <FieldLabel htmlFor="body">{t('Text')}</FieldLabel>
                                <Textarea
                                    key={key('body')}
                                    id="body"
                                    name="body"
                                    rows={8}
                                    maxLength={10000}
                                    defaultValue={values.body}
                                    aria-invalid={errors.body ? true : undefined}
                                />
                                <FieldError>{errors.body}</FieldError>
                            </Field>
                        </FormSection>
                        <FormFooter>
                            <Button variant="outline" asChild>
                                <Link href={back}>{t('Cancel')}</Link>
                            </Button>
                            <Button type="submit" disabled={processing}>
                                {t('Save')}
                            </Button>
                        </FormFooter>
                    </>
                )}
            </InertiaForm>

            {note && (
                <DeleteSection
                    title={t('Delete note')}
                    description={t('The note is gone for everyone. The audit log keeps what it said.')}
                    question={t('Delete “:title”?', { title: note.title })}
                    cancel={t('Cancel')}
                    confirm={t('Delete')}
                    destroy={note.destroy}
                />
            )}
        </>
    );
}

/** The note as the fields hold it, or empty ones. */
function shownAs(note: PageProps<'notes/Form'>['note']): Written {
    return { title: oneLine(note?.title ?? ''), body: lines(note?.body ?? '') };
}

function entered(data: Record<string, unknown>): Written {
    const { title, body } = data as Written;

    return { title: oneLine(title), body: lines(body) };
}

/** Only what its user changed, so whatever someone else changed since the form was opened stays. */
function changes(written: Written, shown: Written): Partial<Written> {
    return {
        ...(written.title !== shown.title && { title: written.title }),
        ...(written.body !== shown.body && { body: written.body }),
    };
}

Form.layout = breadcrumb('Notes');
