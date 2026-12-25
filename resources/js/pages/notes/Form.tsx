import { DeleteSection } from '@/components/delete-section';
import { FormFooter, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { TextField } from '@/components/text-field';
import { Button } from '@/components/ui/button';
import { Field, FieldError, FieldLabel } from '@/components/ui/field';
import { Textarea } from '@/components/ui/textarea';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { Form as InertiaForm, Link } from '@inertiajs/react';
import { type PageProps } from '@/wayfinder/pages';

export default function Form({ note, action, back }: PageProps<'notes/Form'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={note ? note.title : t('New note')} />

            <InertiaForm action={action} method={note ? 'put' : 'post'} className="flex flex-col gap-6">
                {({ errors, processing }) => (
                    <>
                        <FormSection
                            title={t('Note')}
                            description={t(
                                'A note the whole team reads. Whoever may keep notes changes and deletes every note.',
                            )}
                        >
                            <TextField
                                id="title"
                                name="title"
                                label={t('Title')}
                                error={errors.title}
                                required
                                maxLength={200}
                                autoFocus={!note}
                                defaultValue={note?.title}
                            />
                            <Field data-invalid={errors.body ? true : undefined}>
                                <FieldLabel htmlFor="body">{t('Text')}</FieldLabel>
                                <Textarea
                                    id="body"
                                    name="body"
                                    rows={8}
                                    maxLength={10000}
                                    defaultValue={note?.body ?? ''}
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

Form.layout = breadcrumb('Notes');
