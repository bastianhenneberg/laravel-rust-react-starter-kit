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
import { type ComponentProps, Fragment } from 'react';

export default function Modules({ modules, devtools, monitoring }: PageProps<'super-admin/Modules'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={t('app.super_admin.modules.title')} description={t('app.super_admin.modules.hint')} />

            <ItemGroup className="rounded-xl border has-data-[size=sm]:gap-0">
                {modules.map((module, index) => (
                    <Fragment key={module.name}>
                        {index > 0 && <ItemSeparator className="my-0" />}
                        <Item asChild size="sm" role="listitem" className="rounded-none">
                            <label>
                                <ItemMedia>
                                    <NavIcon name={module.icon} className="size-5 text-muted-foreground" />
                                </ItemMedia>
                                <ItemContent>
                                    <ItemTitle>{module.title}</ItemTitle>
                                </ItemContent>
                                <ItemActions>
                                    <StateSwitch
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

            {monitoring && (
                <FormSection
                    title={t('app.super_admin.monitoring.section')}
                    description={t('app.super_admin.monitoring.hint')}
                >
                    <Field orientation="horizontal">
                        <FieldLabel htmlFor="monitoring">{t('app.super_admin.monitoring.label')}</FieldLabel>
                        <StateSwitch
                            id="monitoring"
                            checked={monitoring.recording}
                            onCheckedChange={(recording) =>
                                router.put(monitoring.href, { recording }, { preserveScroll: true })
                            }
                        />
                    </Field>
                    {monitoring.monitor && (
                        <TextLink href={monitoring.monitor}>{t('app.super_admin.monitoring.open')}</TextLink>
                    )}
                </FormSection>
            )}

            {devtools && (
                <FormSection
                    title={t('app.super_admin.devtools.section')}
                    description={t('app.super_admin.devtools.hint')}
                >
                    <Field orientation="horizontal">
                        <FieldLabel htmlFor="devtools">{t('app.super_admin.devtools.label')}</FieldLabel>
                        <StateSwitch
                            id="devtools"
                            checked={devtools.shown}
                            onCheckedChange={(shown) => router.put(devtools.href, { shown }, { preserveScroll: true })}
                        />
                    </Field>
                </FormSection>
            )}
        </>
    );
}

// Every switch of the page says its state in a word right beside it, the same way in the list and in the sections.
function StateSwitch({ checked, ...props }: ComponentProps<typeof Switch> & { checked: boolean }) {
    const { t } = useTranslation();

    return (
        <span className="flex items-center gap-2 text-sm text-muted-foreground">
            {checked ? t('app.super_admin.modules.on') : t('app.super_admin.modules.off')}
            <Switch checked={checked} {...props} />
        </span>
    );
}

Modules.layout = breadcrumb('app.super_admin.modules.title');
