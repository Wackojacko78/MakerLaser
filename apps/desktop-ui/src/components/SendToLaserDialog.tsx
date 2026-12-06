import { useEffect, useState } from 'react';
import { toDataURL } from 'qrcode';
import { errorMessage } from '@/lib/format';
import { buildPhoneUrl, selectDefaultAddress } from '@/lib/sendToLaser';
import type { PreparedJobManifest, SendPairing } from '@/types/domain';

interface Props {
  manifest: PreparedJobManifest;
  pairing: SendPairing;
  onClose: () => void;
}

/** The desktop pairing panel: job summary, LAN address choice and the QR code. */
export function SendToLaserDialog({ manifest, pairing, onClose }: Props) {
  const [selectedIp, setSelectedIp] = useState<string | null>(() =>
    selectDefaultAddress(pairing.addresses),
  );
  const [qr, setQr] = useState<string | null>(null);
  const [qrError, setQrError] = useState<string | null>(null);

  let url: string | null = null;
  let urlError: string | null = null;
  if (selectedIp) {
    try {
      url = buildPhoneUrl(selectedIp, pairing.port, pairing.token);
    } catch (error) {
      urlError = errorMessage(error);
    }
  }

  useEffect(() => {
    if (!url) {
      setQr(null);
      setQrError(null);
      return;
    }
    let cancelled = false;
    setQr(null);
    setQrError(null);
    toDataURL(url, { errorCorrectionLevel: 'M', margin: 1, width: 280 })
      .then((data) => {
        if (!cancelled) setQr(data);
      })
      .catch(() => {
        if (!cancelled) setQrError('Could not create the QR code.');
      });
    return () => {
      cancelled = true;
    };
  }, [url]);

  const multiple = pairing.addresses.length > 1;
  const none = pairing.addresses.length === 0;

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-labelledby="send-title">
      <div className="modal send-modal">
        <h2 id="send-title">Send to Laser</h2>

        <div className="send-summary">
          <div>
            <span className="hint">Prepared job</span>
            <b>{manifest.name}</b>
          </div>
          <div>
            <span className="hint">Width × height</span>
            <b>
              {manifest.width_mm.toFixed(1)} × {manifest.height_mm.toFixed(1)} mm
            </b>
          </div>
        </div>

        {none && (
          <p className="banner danger">
            No private LAN address was found. Connect this computer to the same Wi-Fi or Ethernet
            network as the phone, then try again.
          </p>
        )}

        {multiple && (
          <label className="send-address">
            <span className="hint">Which address should the phone use?</span>
            <select
              value={selectedIp ?? ''}
              onChange={(event) => setSelectedIp(event.target.value || null)}
            >
              <option value="" disabled>
                Choose a LAN address…
              </option>
              {pairing.addresses.map((address) => (
                <option key={address.ip} value={address.ip}>
                  {address.name} — {address.ip}
                </option>
              ))}
            </select>
          </label>
        )}

        {!none && !multiple && (
          <p className="hint">Phone address: {pairing.addresses[0].ip}</p>
        )}

        {url ? (
          <>
            <div className="send-ready">Phone remote ready</div>
            <div className="send-qr">
              {qr ? (
                <img src={qr} alt="QR code for the MakerLaser phone remote" width={280} height={280} />
              ) : (
                <div className="send-qr-placeholder">{qrError ?? 'Creating QR code…'}</div>
              )}
            </div>
            <p className="hint">
              Open this on a phone connected to the same Wi-Fi as this computer.
            </p>
            <div className="send-url">
              <code>{url}</code>
            </div>
          </>
        ) : (
          !none && (
            <p className="hint">
              {multiple && !selectedIp
                ? 'Choose the address shown above to create the QR code.'
                : (urlError ?? 'The phone URL could not be created.')}
            </p>
          )
        )}

        <div className="modal-actions">
          <button onClick={onClose}>Done</button>
        </div>
      </div>
    </div>
  );
}
