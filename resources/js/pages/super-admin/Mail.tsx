import { FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { Field, FieldDescription, FieldError } from '@/components/ui/field';
import { breadcrumb, type TranslationKey, useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { router, usePage } from '@inertiajs/react';
import { CircleAlert, CircleCheck } from 'lucide-react';
import { useState } from 'react';

const STATE_TEXTS: Record<'untested' | 'working', TranslationKey> = {
    untested: 'app.mail_setup.untested',
    working: 'app.mail_setup.working',
};

export default function Mail({ mail, test_mail }: PageProps<'super-admin/Mail'>) {
    const { t, locale } = useTranslation();
    const { props, flash } = usePage();
    const error = props.errors.mail;
    const [sending, setSending] = useState(false);
    const { state } = mail;

    return (
        <>
            <PageHeader title={t('app.mail_setup.title')} description={t('app.mail_setup.description')} />

            <FormSection
                title={t('app.mail_setup.section')}
                description={t(state.status === 'working' ? 'app.mail_setup.hint' : 'app.mail_setup.hint_untested')}
            >
                <Field data-invalid={error ? true : undefined}>
                    {state.status === 'missing' ? (
                        <p className="flex items-center gap-2 text-sm">
                            <CircleAlert className="size-4 text-destructive" aria-hidden />
                            {t('app.mail_setup.missing')}
                        </p>
                    ) : (
                        <div className="grid gap-1 text-sm">
                            <p className="flex items-center gap-2 font-medium">
                                {state.status === 'working' ? (
                                    <CircleCheck className="size-4 text-primary" aria-hidden />
                                ) : (
                                    <CircleAlert className="size-4 text-destructive" aria-hidden />
                                )}
                                {t(STATE_TEXTS[state.status], { mailer: mail.mailer, from: mail.from })}
                            </p>
                            {state.status === 'working' && (
                                <FieldDescription>
                                    {t('app.mail_setup.tested_at', {
                                        date: new Date(state.tested_at).toLocaleString(locale, {
                                            dateStyle: 'medium',
                                            timeStyle: 'short',
                                        }),
                                    })}
                                </FieldDescription>
                            )}
                            {flash.mail_error && (
                                <FieldDescription className="break-words">
                                    {t('app.mail_setup.error')} {flash.mail_error}
                                </FieldDescription>
                            )}
                        </div>
                    )}
                    <FieldError>{error}</FieldError>
                    {state.status !== 'missing' && (
                        <div>
                            <Button
                                type="button"
                                variant="outline"
                                disabled={sending}
                                onClick={() =>
                                    router.post(test_mail, undefined, {
                                        preserveScroll: true,
                                        onStart: () => setSending(true),
                                        onFinish: () => setSending(false),
                                    })
                                }
                            >
                                {t('app.mail_setup.send_test')}
                            </Button>
                        </div>
                    )}
                </Field>
            </FormSection>
        </>
    );
}

Mail.layout = breadcrumb('app.mail_setup.title');
