import { DeleteSection } from '@/components/delete-section';
import { FormFooter, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { Field, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { Form as InertiaForm, Link } from '@inertiajs/react';
import { type PageProps } from '@/wayfinder/pages';

export default function Form({ note, action, back }: PageProps<'notes/Form'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={note ? note.title : t('app.notes.new')} />

            <InertiaForm action={action} method={note ? 'put' : 'post'} className="flex flex-col gap-6">
                {({ errors, processing }) => (
                    <>
                        <FormSection title={t('app.notes.note')} description={t('app.notes.note_hint')}>
                            <Field data-invalid={errors.title ? true : undefined}>
                                <FieldLabel htmlFor="title">{t('app.notes.title_field')}</FieldLabel>
                                <Input
                                    id="title"
                                    name="title"
                                    required
                                    maxLength={200}
                                    autoFocus={!note}
                                    defaultValue={note?.title}
                                    aria-invalid={errors.title ? true : undefined}
                                />
                                <FieldError>{errors.title}</FieldError>
                            </Field>
                            <Field data-invalid={errors.body ? true : undefined}>
                                <FieldLabel htmlFor="body">{t('app.notes.body')}</FieldLabel>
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
                                <Link href={back}>{t('app.notes.cancel')}</Link>
                            </Button>
                            <Button type="submit" disabled={processing}>
                                {t('app.notes.save')}
                            </Button>
                        </FormFooter>
                    </>
                )}
            </InertiaForm>

            {note && (
                <DeleteSection
                    title={t('app.notes.delete')}
                    description={t('app.notes.delete_hint')}
                    question={t('app.notes.delete_title', { title: note.title })}
                    cancel={t('app.notes.cancel')}
                    confirm={t('app.notes.delete_confirm')}
                    destroy={note.destroy}
                />
            )}
        </>
    );
}

Form.layout = breadcrumb('app.notes.title');
