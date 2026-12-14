import { TextField } from '@/components/text-field';
import { edit } from '@/actions/app/http/handlers/profile';
import { FormActions, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { Form, Link } from '@inertiajs/react';

// `action` is the signed link from the mail, which only the server can sign.
export default function ConfirmEmail({ email, action }: PageProps<'profile/ConfirmEmail'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={t('app.email_change.confirm_title')} />

            <Form action={action} method="put">
                {({ errors, processing }) => (
                    <FormSection
                        title={t('app.email_change.confirm_email')}
                        description={t('app.email_change.confirm_description')}
                    >
                        <TextField
                            id="email"
                            type="email"
                            label={t('auth.login.email')}
                            value={email}
                            readOnly
                            error={errors.email}
                        />
                        <FormActions>
                            <Button variant="outline" asChild>
                                <Link href={edit.url()}>{t('app.email_change.back')}</Link>
                            </Button>
                            <Button type="submit" disabled={processing}>
                                {t('app.email_change.confirm_submit')}
                            </Button>
                        </FormActions>
                    </FormSection>
                )}
            </Form>
        </>
    );
}

ConfirmEmail.layout = breadcrumb('app.profile.title');
