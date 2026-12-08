import { FormSection } from '@/components/form-section';
import { NavIcon } from '@/components/nav-icon';
import { PageHeader } from '@/components/page-header';
import TextLink from '@/components/text-link';
import { Field, FieldLabel } from '@/components/ui/field';
import { Item, ItemActions, ItemContent, ItemGroup, ItemMedia, ItemSeparator, ItemTitle } from '@/components/ui/item';
import { Switch } from '@/components/ui/switch';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { router } from '@inertiajs/react';
import { Fragment } from 'react';

export default function Modules({ modules, devtools, monitoring }: PageProps<'super-admin/Modules'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={t('app.super_admin.modules.title')} description={t('app.super_admin.modules.hint')} />

            <ItemGroup className="rounded-xl border">
                {modules.map((module, index) => (
                    <Fragment key={module.name}>
                        {index > 0 && <ItemSeparator />}
                        <Item asChild size="sm" role="listitem" className="rounded-none">
                            <label>
                                <ItemMedia>
                                    <NavIcon name={module.icon} className="size-5 text-muted-foreground" />
                                </ItemMedia>
                                <ItemContent>
                                    <ItemTitle>{module.title}</ItemTitle>
                                </ItemContent>
                                <ItemActions className="text-muted-foreground">
                                    {module.enabled
                                        ? t('app.super_admin.modules.on')
                                        : t('app.super_admin.modules.off')}
                                    <Switch
                                        checked={module.enabled}
                                        onCheckedChange={(enabled) =>
                                            router.put(module.href, { enabled }, { preserveScroll: true })
                                        }
                                    />
                                </ItemActions>
                            </label>
                        </Item>
                    </Fragment>
                ))}
            </ItemGroup>

            <FormSection
                title={t('app.super_admin.monitoring.section')}
                description={t('app.super_admin.monitoring.hint')}
            >
                <Field orientation="horizontal">
                    <Switch
                        id="monitoring"
                        checked={monitoring.recording}
                        onCheckedChange={(recording) =>
                            router.put(monitoring.href, { recording }, { preserveScroll: true })
                        }
                    />
                    <FieldLabel htmlFor="monitoring">{t('app.super_admin.monitoring.label')}</FieldLabel>
                    <span className="text-sm text-muted-foreground">
                        {monitoring.recording ? t('app.super_admin.modules.on') : t('app.super_admin.modules.off')}
                    </span>
                </Field>
                {monitoring.monitor && (
                    <TextLink href={monitoring.monitor}>{t('app.super_admin.monitoring.open')}</TextLink>
                )}
            </FormSection>

            {devtools && (
                <FormSection
                    title={t('app.super_admin.devtools.section')}
                    description={t('app.super_admin.devtools.hint')}
                >
                    <Field orientation="horizontal">
                        <Switch
                            id="devtools"
                            checked={devtools.shown}
                            onCheckedChange={(shown) => router.put(devtools.href, { shown }, { preserveScroll: true })}
                        />
                        <FieldLabel htmlFor="devtools">{t('app.super_admin.devtools.label')}</FieldLabel>
                    </Field>
                </FormSection>
            )}
        </>
    );
}

Modules.layout = breadcrumb('app.super_admin.modules.title');
