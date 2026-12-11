import { FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Item, ItemSeparator } from '@/components/ui/item';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { breadcrumb, type TranslationKey, useTranslation } from '@/lib/i18n';
import { type PageProps, type Theme as ThemeName } from '@/wayfinder/pages';
import { router, usePage } from '@inertiajs/react';
import { Fragment } from 'react';

const THEME_NAMES: Record<ThemeName, TranslationKey> = {
    standard: 'app.super_admin.theme.standard',
    blue: 'app.super_admin.theme.blue',
    warm: 'app.super_admin.theme.warm',
};

export default function Theme({ choices, action }: PageProps<'super-admin/Theme'>) {
    const { t } = useTranslation();
    const { theme } = usePage().props;

    return (
        <>
            <PageHeader title={t('app.super_admin.theme.title')} />

            <FormSection title={t('app.super_admin.theme.section')} description={t('app.super_admin.theme.hint')}>
                <RadioGroup
                    value={theme}
                    onValueChange={(choice) => router.put(action, { theme: choice }, { preserveScroll: true })}
                    aria-label={t('app.super_admin.theme.title')}
                    className="gap-0 rounded-xl border"
                >
                    {choices.map((choice, index) => (
                        <Fragment key={choice}>
                            {index > 0 && <ItemSeparator className="my-0" />}
                            <Item asChild size="sm" className="rounded-none">
                                <Label>
                                    <RadioGroupItem value={choice} />
                                    {t(THEME_NAMES[choice])}
                                </Label>
                            </Item>
                        </Fragment>
                    ))}
                </RadioGroup>
            </FormSection>
        </>
    );
}

Theme.layout = breadcrumb('app.super_admin.theme.title');
