import { useCallback, useEffect, useState } from "react";
import { flushSync } from "react-dom";

import { logger } from "@/infra/logger";
import { soundService } from "@/ui/sound/soundService";

/** A message of the form, for its component to translate. */
export interface FormMessage {
  key: string;
  params?: Record<string, string | number>;
}

/**
 * Options for useCreateEntityForm hook
 */
interface UseCreateEntityFormOptions<TFields, TFormData> {
  /** Entity name for logging (e.g., "patient", "fund") */
  entityName: string;
  /** Initial field values */
  initialFields: TFields;
  /** Optional initial query to pre-populate a field */
  initialQuery?: string;
  /** Field name to pre-populate with initialQuery */
  queryField?: keyof TFields;
  /** Transform fields to form data for submission */
  toFormData: (fields: TFields) => TFormData;
  /**
   * Submit handler: the backend judges the form (TODO-024) and the handler
   * returns the messages to show under the refused fields, none on success, or null when the
   * user goes back to the form: nothing is refused and it stays.
   */
  onSubmit: (data: TFormData) => Promise<Record<string, FormMessage> | null>;
  /** The field that takes the focus when the user goes back to the form. */
  firstFieldId?: string;
  /** Callback when form is closed */
  onClose: () => void;
}

/**
 * Generic hook for create entity forms.
 * Handles field state, the backend's refusals, loading and submit workflow.
 */
export function useCreateEntityForm<TFields extends Record<string, unknown>, TFormData>({
  entityName,
  initialFields,
  initialQuery,
  queryField,
  toFormData,
  onSubmit,
  firstFieldId,
  onClose,
}: UseCreateEntityFormOptions<TFields, TFormData>) {
  const [fields, setFields] = useState<TFields>(initialFields);
  const [errors, setErrors] = useState<Record<string, FormMessage>>({});
  const [isSubmitting, setIsSubmitting] = useState(false);

  useEffect(() => {
    if (initialQuery && queryField) {
      setFields((prev) => ({ ...prev, [queryField]: initialQuery }));
    }
  }, [initialQuery, queryField]);

  // A refused field's message clears once that field is edited (PRO-120).
  const updateField = useCallback(<K extends keyof TFields>(field: K, value: TFields[K]) => {
    setFields((prev) => ({ ...prev, [field]: value }));
    setErrors((prev) => {
      if (!(field in prev)) return prev;
      const { [field as string]: _cleared, ...rest } = prev;
      return rest;
    });
  }, []);

  const reset = useCallback(() => {
    logger.debug("Entity form: resetting", { kind: entityName });
    setFields(initialFields);
    setErrors({});
    setIsSubmitting(false);
  }, [entityName, initialFields]);

  const handleSubmit = useCallback(
    async (e: React.FormEvent) => {
      e.preventDefault();
      setErrors({});
      setIsSubmitting(true);
      try {
        const formData = toFormData(fields);
        // The form's values stay out of the log: they are a person's name and SSN.
        logger.info("Entity form: submitting", { kind: entityName });
        const refused = await onSubmit(formData);
        if (!refused) {
          // The fields are disabled while the form is sent: usable before one takes the focus.
          flushSync(() => setIsSubmitting(false));
          if (firstFieldId) document.getElementById(firstFieldId)?.focus();
          return;
        }
        if (Object.keys(refused).length > 0) {
          soundService.play("refused");
          setErrors(refused);
          return;
        }
        reset();
        onClose();
      } catch (error) {
        logger.error("Entity form: submission failed", { kind: entityName, error });
        // The caught error's text may quote the form or a library: the user gets a message of ours (#465)
        soundService.play("refused");
        setErrors({ submit: { key: "common:error.unknown" } });
      } finally {
        setIsSubmitting(false);
      }
    },
    [entityName, fields, toFormData, onSubmit, firstFieldId, onClose, reset],
  );

  const handleClose = useCallback(() => {
    reset();
    onClose();
  }, [reset, onClose]);

  return { fields, updateField, errors, isSubmitting, handleSubmit, handleClose, reset };
}
